//! The sheets of the robin feeder as PatioCNC projects. Each is one setup: a board, its tools and its operations in cutting order.
use super::design::*;
use super::notes;
use patiocnc_core::curve::Contour;
use patiocnc_core::flute::{Curve, Flute, Profile};
use patiocnc_core::ids::{self, LayerId, ObjectId, OperationId};
use patiocnc_core::model::{
    CustomFeeds, GridArray, Layer, LoopData, Operation, PlugPiece, ProjectData, ProjectFile,
    Relief, ShapeGroup, TextSpec,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, BoolOp};
use patiocnc_core::text::{text_loops, Align, TextStyle};
use patiocnc_core::{arrays, pieces};

const LARGE: &str = "6 mm flat end mill";
const SMALL: &str = "1/8″ flat end mill";
const VBIT: &str = "60° V-bit (1/4″)";
const BALL: &str = "6 mm ball nose";

/// The board of a panel: its length runs up the robin.
const BOARD: Pt = [300.0, 200.0];
/// Z = 0 of the feeder on the board, and the line the board is turned over about.
const FOOT_X: f64 = 14.0;
const MIDDLE: f64 = 100.0;

/// A panel lies with its outside up (then the robin's right is down the board), or with its inside up after a turn about its length.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Outside,
    Inside,
}
impl Face {
    fn at(self, p: Pt) -> Pt {
        let y = if self == Face::Outside { -p[0] } else { p[0] };
        [FOOT_X + p[1], MIDDLE + y]
    }
    fn contour(self, c: &Contour) -> LoopData {
        let mut l = LoopData::default();
        l.set_native(moved(c, |p| self.at(p)), None)
            .expect("a mapped outline");
        l
    }
}

fn moved(c: &Contour, f: impl Fn(Pt) -> Pt) -> Contour {
    use patiocnc_core::curve::Seg;
    let mut out = Contour::new(f(c.start));
    for s in &c.segs {
        out = match *s {
            Seg::Line { to } => out.line(f(to)),
            Seg::Cubic { c1, c2, to } => out.cubic(f(c1), f(c2), f(to)),
            Seg::Arc { .. } => unreachable!("the outlines are cubics"),
        };
    }
    out.close().expect("it was closed")
}

struct Sheet {
    d: ProjectData,
}

impl Sheet {
    fn new(w: f64, h: f64, t: f64, mat: &str, cut: &str) -> Self {
        let mut d = shapes::blank_project().data;
        (d.stock.w, d.stock.h, d.stock.t) = (w, h, t);
        (d.stock.mat, d.stock.cut) = (mat.into(), cut.into());
        for t in &mut d.tools {
            // the same file on every run, and the cutting length the deepest cuts need
            let (id, flute) = match t.name.as_str() {
                LARGE => ("robin-flat-6", 22.0),
                SMALL => ("robin-flat-3", 15.0),
                VBIT => ("robin-v60", 0.0),
                BALL => ("robin-ball-6", 22.0),
                _ => continue,
            };
            t.id = id.into();
            t.flute = flute;
        }
        d.tools.retain(|t| t.id.starts_with("robin-"));
        Sheet { d }
    }

    /// A new operation on a layer of its own; `pass` 0 keeps the tool's.
    fn op(&mut self, name: &str, kind: OpKind, depth: f64, tool: &str, pass: f64) -> OperationId {
        let t = self.d.tools.iter().find(|t| t.name == tool);
        let mut p = shapes::default_op_params(&t.expect("a starter tool").id);
        p.kind = kind;
        p.depth = depth;
        p.through = depth >= self.d.stock.t;
        p.pass_depth = (pass > 0.0).then_some(pass);
        let id = self.d.new_operation_id();
        self.d.ops.push(Operation {
            name: name.into(),
            id,
            p,
        });
        id
    }
    fn set(&mut self, id: OperationId, f: impl FnOnce(&mut patiocnc_core::model::OpParams)) {
        f(&mut self
            .d
            .ops
            .iter_mut()
            .find(|o| o.id == id)
            .expect("an operation")
            .p);
    }
    fn layer(&mut self, name: &str, color: &str) -> LayerId {
        let id = LayerId::from_wire(self.d.layers.len() as i64 + 1);
        self.d.layers.push(Layer {
            id,
            name: name.into(),
            color: color.into(),
            hidden: false,
            locked: false,
        });
        id
    }
    fn add(&mut self, name: &str, lay: LayerId, mut l: LoopData, ops: &[OperationId]) -> ObjectId {
        l.id = ids::fresh(&mut self.d);
        l.name = name.into();
        l.lay = Some(lay);
        for &o in ops {
            l.add_operation(o);
        }
        self.d.loops.push(l);
        self.d.loops.last().expect("just added").id
    }
    fn circle(
        &mut self,
        name: &str,
        lay: LayerId,
        c: Pt,
        dia: f64,
        ops: &[OperationId],
    ) -> ObjectId {
        let l = shapes::circle_shape(c, dia / 2.0).expect("a circle");
        self.add(name, lay, l, ops)
    }
    /// Editable lettering, `turn` degrees about the middle of its baseline.
    fn text(&mut self, words: &str, cap: f64, lay: LayerId, at: Pt, turn: f64, op: OperationId) {
        let style = TextStyle {
            kerning: true,
            ..TextStyle::plain(cap, cap * 0.08, Align::Center)
        };
        let font = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
        let letters = text_loops(font, 0, words, style, at, Some(op)).expect("the bundled font");
        let gid = self.d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        self.d.groups.push(ShapeGroup {
            id: gid,
            name: format!("Text: {words}"),
            locked: false,
            linked: None,
            generated: None,
            text: Some(TextSpec {
                content: words.into(),
                font: "Inter SemiBold".into(),
                size: cap,
                spacing: style.spacing_mm,
                word_spacing: 0.0,
                kerning: true,
                align: Align::Center,
                flow: style.flow,
                radius: 0.0,
                arc_deg: 90.0,
                arc_in: false,
                fit_width: 0.0,
                shadow: [0.0, 0.0],
                path: vec![],
                outside: false,
                path_src: None,
            }),
        });
        for mut l in letters {
            shapes::rotate_about(&mut l, at[0], at[1], turn);
            l.id = ids::fresh(&mut self.d);
            l.grp = Some(gid);
            l.lay = Some(lay);
            self.d.loops.push(l);
        }
    }
    /// Holding tabs at chosen places instead of evenly spread, away from the details.
    fn tabs_at(&mut self, op: OperationId, shape: ObjectId, at: &[Pt]) {
        let l = &self.d.loops;
        let tabs = at
            .iter()
            .map(|&p| shapes::tab_anchor(l, shape, p).expect("a shape"));
        let tabs = tabs.collect();
        self.set(op, |p| p.tab_pts = Some(tabs));
    }
    /// The last cut: the outline with its edge broken by the V-bit while the tabs still hold the part.
    fn cut_out(&mut self, name: &str, lay: LayerId, outline: LoopData, tabs: f64) -> ObjectId {
        let t = self.d.stock.t;
        let out = self.op("Cut out", OpKind::Outside, t, LARGE, 2.5);
        self.set(out, |p| {
            (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(tabs), Some(7.0), Some(3.0));
        });
        let edge = self.op("Soften the edge", OpKind::Chamfer, 1.0, VBIT, 0.0);
        self.add(name, lay, outline, &[out, edge])
    }
    fn done(mut self, notes: String) -> ProjectFile {
        self.d.notes = notes;
        ids::normalize(&mut self.d);
        self.d.act = self.d.ops.first().map(|o| o.id);
        let mut f = shapes::blank_project();
        f.data = self.d;
        f
    }
}

fn poly(p: &[Pt], closed: bool) -> LoopData {
    shapes::new_poly(p, closed, None).expect("a drawn outline has points")
}
fn boxed(c: Pt, w: f64, h: f64) -> LoopData {
    let (x, y) = (w / 2.0, h / 2.0);
    shapes::new_rect([c[0] - x, c[1] - y], [c[0] + x, c[1] + y], 0.0, None)
}
/// A strip of `width` from `a` to `b`, `a` and `b` in the middle of its ends.
fn strip(a: Pt, b: Pt, width: f64) -> [Pt; 4] {
    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
    let n = [
        (a[1] - b[1]) / l * width / 2.0,
        (b[0] - a[0]) / l * width / 2.0,
    ];
    [
        [a[0] + n[0], a[1] + n[1]],
        [a[0] - n[0], a[1] - n[1]],
        [b[0] - n[0], b[1] - n[1]],
        [b[0] + n[0], b[1] + n[1]],
    ]
}

/// The four holes for the dowels that hold a panel's board in place when it is turned over: a turn swaps them two by two.
const PINS: [Pt; 4] = [[12.0, 12.0], [288.0, 12.0], [12.0, 188.0], [288.0, 188.0]];

/// Grooves for the wings and the panes, mortises for the feet: the same for the front and the back.
pub fn inside() -> ProjectFile {
    let mut s = Sheet::new(BOARD[0], BOARD[1], T, "wood", "softwood");
    let (hold, fit, look) = (
        s.layer("Locating holes", "#c0392b"),
        s.layer("Joints", "#2471a3"),
        s.layer("Outline (cut from the other side)", "#8a8a8a"),
    );
    let on = |p: Pt| Face::Inside.at(p);
    let wings = s.op("Grooves for the wings", OpKind::Pocket, GROOVE, LARGE, 2.0);
    s.set(wings, |p| p.corners = Some("dogbone".into()));
    let holes = s.op(
        "Holes for dowels, pole and cord",
        OpKind::Bore,
        T,
        SMALL,
        1.5,
    );
    s.set(holes, |p| p.helix_a = Some(8.0));
    let panes = s.op(
        "Grooves for the panes, and drains",
        OpKind::Pocket,
        GROOVE,
        SMALL,
        1.0,
    );
    let feet = s.op("Mortises for the feet", OpKind::Pocket, T, SMALL, 1.5);
    s.set(feet, |p| p.corners = Some("dogbone".into()));

    // both grooves run out over the shoulders, so a wing slides in from above
    let mid = inner() + T / 2.0;
    let wing = |side: f64| {
        let ends = [on_wing(side, mid, REST), on_wing(side, mid, 226.0)];
        poly(&strip(ends[0], ends[1], T + WING_PLAY).map(on), true)
    };
    let cross = shapes::combine(&[&wing(1.0), &wing(-1.0)], BoolOp::Union, false);
    assert_eq!(cross.len(), 1, "the grooves cross once");
    for l in cross {
        s.add("Wing grooves", fit, l, &[wings]);
    }
    for (side, name) in [(1.0, "right"), (-1.0, "left")] {
        let m = PANE_FOOT[0] - PANE / 2.0;
        let up = 192.0;
        let ends = [
            [side * m, PANE_FOOT[1]],
            [side * (m + PANE_LEAN * up), PANE_FOOT[1] + up],
        ];
        let l = poly(&strip(ends[0], ends[1], PANE + PANE_PLAY).map(on), true);
        s.add(&format!("Pane groove, {name}"), fit, l, &[panes]);
        // rain that finds its way into the groove leaves at the shoulder
        let ends = [on_wing(side, mid, REST + 2.0), on_wing(side, mid, 14.0)];
        let l = poly(&strip(ends[0], ends[1], PANE + PANE_PLAY).map(on), true);
        s.add(&format!("Drain, {name}"), fit, l, &[panes]);
        let c = on([side * FOOT_AT, TRAY_TOP - T / 2.0]);
        let l = boxed(c, T + TENON_PLAY, FOOT + TENON_PLAY);
        s.add(&format!("Mortise, {name}"), fit, l, &[feet]);
    }
    for (i, p) in PINS.into_iter().enumerate() {
        s.circle(&format!("Dowel hole {}", i + 1), hold, p, 6.0, &[holes]);
    }
    s.circle("Ridge pole", fit, on(BEAK), POLE, &[holes]);
    s.circle("Cord", fit, on(CORD), 5.0, &[holes]);
    s.add("Robin", look, Face::Inside.contour(&robin()), &[]);
    s.done(notes::inside())
}

/// The robin's face: the inlaid breast, eyes and feathers, then the outline.
pub fn front() -> ProjectFile {
    let mut s = Sheet::new(BOARD[0], BOARD[1], T, "wood", "softwood");
    let (red, carve, out) = (
        s.layer("Breast", "#c0392b"),
        s.layer("Eyes and feathers", "#6e4b2a"),
        s.layer("Outline", "#2471a3"),
    );
    let on = |p: Pt| Face::Outside.at(p);
    let id = s.add("Red breast", red, Face::Outside.contour(&breast()), &[]);
    let sel: Selection = [id].into_iter().collect();
    shapes::linked::add_inlay(&mut s.d, &sel, Some(red)).expect("the breast is closed");
    let (pocket, plug) = (s.d.ops[0].id, s.d.ops[1].id);
    for (o, name) in [
        (pocket, "Pocket for the breast"),
        (plug, "The breast, from red wood"),
    ] {
        s.set(o, |p| {
            p.depth = 3.0;
            p.tool = "robin-v60".into();
            p.tool2 = Some("robin-flat-6".into());
        });
        s.d.ops
            .iter_mut()
            .find(|p| p.id == o)
            .expect("just made")
            .name = name.into();
    }
    s.set(pocket, |p| {
        p.pause = Some("Glue in the breast and level it, then resume".into())
    });
    let piece = PlugPiece {
        w: 180.0,
        h: 146.0,
        t: 5.0,
        mat: "darkwood".into(),
        same: false,
        ..pieces::default_piece(&s.d.stock)
    };
    let center_mm = [piece.w / 2.0, piece.h / 2.0];
    s.set(plug, |p| p.piece = Some(piece));
    let sources = vec![id];
    let plug = Feature::InlayPlug {
        pocket,
        plug,
        sources,
        center_mm,
    };
    let group = s.d.groups[0].id;
    shapes::linked::put(&mut s.d, Some(group), plug, Some(red)).expect("the blank holds it");

    let beak = s.op(
        "Beak hole and nest for the knot",
        OpKind::Bore,
        5.0,
        LARGE,
        2.0,
    );
    s.circle("Nest for the knot", carve, on(CORD), KNOT, &[beak]);
    s.circle("Beak", carve, on(BEAK), POLE, &[beak]);
    let eyes = s.op("Eyes", OpKind::VCarve, 2.0, VBIT, 0.0);
    let strokes = s.op("Belly feathers", OpKind::Flute, 2.0, VBIT, 0.0);
    s.set(strokes, |p| {
        p.flute = Some(Flute {
            profile: Profile::Taper {
                inl: 2.5,
                out: 7.0,
                curve: Curve::Smooth,
            },
            ..Flute::default()
        });
    });
    for (side, name) in [(-1.0, "left"), (1.0, "right")] {
        s.circle(
            &format!("Eye, {name}"),
            carve,
            on([side * EYE[0], EYE[1]]),
            13.0,
            &[eyes],
        );
        // the light in both eyes comes from the same side
        let glint = on([side * EYE[0] + 1.9, EYE[1] + 2.1]);
        s.circle(&format!("Glint, {name}"), carve, glint, 3.4, &[eyes]);
    }
    for p in belly() {
        s.add("Feather", carve, poly(&p.map(on), false), &[strokes]);
    }
    s.cut_out("Robin", out, Face::Outside.contour(&robin()), 5.0);
    s.done(notes::front())
}

/// The back: a wreath round three words that the maker can change.
pub fn back() -> ProjectFile {
    let mut s = Sheet::new(BOARD[0], BOARD[1], T, "wood", "softwood");
    let (words, leaf, out) = (
        s.layer("Lettering", "#c0392b"),
        s.layer("Wreath", "#3d7a37"),
        s.layer("Outline", "#2471a3"),
    );
    let on = |p: Pt| Face::Outside.at(p);
    let letters = s.op("Lettering", OpKind::VCarve, 3.0, VBIT, 0.0);
    let leaves = s.op("Leaves and berries", OpKind::VCarve, 3.0, VBIT, 0.0);
    let stems = s.op("Stems", OpKind::Flute, 1.9, VBIT, 0.0);
    s.set(stems, |p| {
        p.flute = Some(Flute {
            profile: Profile::Taper {
                inl: 4.0,
                out: 110.0,
                curve: Curve::Linear,
            },
            ..Flute::default()
        });
    });
    let nest = s.op("Nest for the knot", OpKind::Bore, 5.0, LARGE, 2.0);
    s.circle("Nest for the knot", leaf, on(CORD), KNOT, &[nest]);
    for (line, z) in [("EARLY", 138.0), ("BIRDS", 122.0), ("WELCOME", 106.0)] {
        s.text(line, 10.0, words, on([0.0, z]), -90.0, letters);
    }
    let w = wreath();
    for side in [1.0, -1.0] {
        let m = |p: Pt| on([side * p[0], p[1]]);
        let stem: Vec<Pt> = w.stem.iter().map(|&p| m(p)).collect();
        s.add("Stem", leaf, poly(&stem, false), &[stems]);
        for &[a, b] in &w.leaves {
            s.add("Leaf", leaf, blade(m(a), m(b)), &[leaves]);
        }
        for &p in &w.berries {
            s.circle("Berry", leaf, m(p), 4.4, &[leaves]);
        }
    }
    s.cut_out("Robin", out, Face::Outside.contour(&robin()), 5.0);
    s.done(notes::back())
}

/// A leaf from its root to its tip: two curves, widest nearer the root.
fn blade(a: Pt, b: Pt) -> LoopData {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let w = 0.36;
    let q = |s: f64, o: f64| [a[0] + s * dx - o * w * dy, a[1] + s * dy + o * w * dx];
    let c = Contour::new(a)
        .cubic(q(0.2, 0.75), q(0.65, 0.6), b)
        .cubic(q(0.65, -0.6), q(0.2, -0.75), a)
        .close()
        .expect("a leaf is closed");
    let mut l = LoopData::default();
    l.set_native(c, None).expect("a leaf is a shape");
    l
}

/// Where a wing lies on its board.
pub fn wing_at(w: Wing) -> (Pt, Pt) {
    let board = [260.0, 200.0];
    (
        board,
        [
            (260.0 - WING_LONG) / 2.0,
            ((200.0 - w.width()) / 2.0 * 10.0).round() / 10.0,
        ],
    )
}

pub fn wing(w: Wing) -> ProjectFile {
    let (board, o) = wing_at(w);
    let mut s = Sheet::new(board[0], board[1], T, "wood", "softwood");
    let (lines, out) = (s.layer("Quills", "#6e4b2a"), s.layer("Outline", "#2471a3"));
    s.d.relief = Some(feathers(w, board, o));
    let carve = s.op("Feathers", OpKind::Relief, CARVED, BALL, 0.0);
    s.set(carve, |p| {
        // the ball takes 2.6 mm of soft wood in one go, 1.2 mm at a time
        p.r_off = true;
        p.tool2 = Some("robin-flat-6".into());
        p.f_so = Some(20.0);
        p.custom = Some(CustomFeeds {
            feed: Some(1500.0),
            ..CustomFeeds::default()
        });
    });
    let quills = s.op("Quills", OpKind::Flute, 2.7, VBIT, 0.0);
    s.set(quills, |p| {
        p.flute = Some(Flute {
            profile: Profile::Ramp {
                start: 0.7,
                curve: Curve::Linear,
            },
            ..Flute::default()
        });
    });
    let at = |p: Pt| [o[0] + p[0], o[1] + p[1]];
    for q in w.quills() {
        s.add("Quill", lines, poly(&q.map(at), false), &[quills]);
    }
    let outline: Vec<Pt> = w.outline().into_iter().map(at).collect();
    let cut = s.op("Cut out", OpKind::Outside, T, LARGE, 2.5);
    s.set(cut, |p| {
        (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(6.0), Some(7.0), Some(3.0));
    });
    let id = s.add("Wing", out, poly(&outline, true), &[cut]);
    let (l, r) = ((WING_LONG - BODY) / 2.0, (WING_LONG + BODY) / 2.0);
    let (low, high, top) = (TIP + 14.0, w.rest() + 45.0, w.width());
    let tabs = [
        [l, low],
        [r, low],
        [0.0, high],
        [WING_LONG, high],
        [60.0, top],
        [167.0, top],
    ];
    s.tabs_at(cut, id, &tabs.map(at));
    s.done(notes::wing(w))
}

/// The feathers as a height map over the whole board, so that what is not carved stays at the top.
fn feathers(w: Wing, board: Pt, o: Pt) -> Relief {
    let res = 0.5;
    let (nx, ny) = ((board[0] / res) as usize, (board[1] / res) as usize);
    let (l, r) = ((WING_LONG - BODY) / 2.0, (WING_LONG + BODY) / 2.0);
    let mut bytes = Vec::with_capacity(nx * ny * 2);
    for j in 0..ny {
        for i in 0..nx {
            let u = (i as f64 + 0.5) * res - o[0];
            let v = (j as f64 + 0.5) * res - o[1];
            // past the sides and below the eave the surface goes on for a cutter's radius, so the ball rolls off the edge
            let near = (l - 4.0..r + 4.0).contains(&u) && v > -4.0;
            let on_tongue = v > w.rest() - 4.0 && !(l..r).contains(&u);
            let depth = if near && !on_tongue {
                w.depth(u.clamp(l + 0.01, r - 0.01), v.max(0.0))
            } else {
                0.0
            };
            let h = (65535.0 * (1.0 - depth / CARVED)).round() as u16;
            bytes.extend(h.to_le_bytes());
        }
    }
    Relief {
        name: "Feathers".into(),
        nx,
        ny,
        res,
        zmax: CARVED,
        hm: base64(&bytes).into(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: true,
    }
}

/// Standard base64, as the project file keeps height maps.
fn base64(d: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            s.push(if i <= c.len() {
                A[(n >> (18 - 6 * i)) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    s
}

/// Where the tray lies: the feeder's Y along the board, its X down it.
pub fn on_tray(p: Pt) -> Pt {
    [150.0 + p[1] - LONG / 2.0, 100.0 - p[0]]
}

/// The tray: two troughs either side of a leaf-shaped rise, drain holes, and tenons that end in toes.
pub fn tray() -> ProjectFile {
    let mut s = Sheet::new(300.0, 200.0, T, "wood", "softwood");
    let (floor, joint, out) = (
        s.layer("Troughs and drains", "#3d7a37"),
        s.layer("Toes", "#c0392b"),
        s.layer("Outline", "#2471a3"),
    );
    let trough = s.op("Troughs", OpKind::Pocket, 5.0, LARGE, 2.5);
    let drains = s.op("Drain holes", OpKind::Bore, T, SMALL, 1.5);
    s.set(drains, |p| p.helix_a = Some(8.0));
    let toes = s.op("Toes", OpKind::Pocket, T, SMALL, 1.5);

    let (x, y) = (TRAY_HALF - 9.0, LONG / 2.0 - 9.0);
    let l = shapes::new_rect([150.0 - y, 100.0 - x], [150.0 + y, 100.0 + x], 10.0, None);
    s.add("Trough", floor, l, &[trough]);
    let (a, b) = (on_tray([0.0, 16.0]), on_tray([0.0, LONG - 16.0]));
    let mid = |k: f64, w: f64| [a[0] + k * (b[0] - a[0]), 100.0 + w];
    let rise = Contour::new(a)
        .cubic(mid(0.25, 22.0), mid(0.75, 22.0), b)
        .cubic(mid(0.75, -22.0), mid(0.25, -22.0), a)
        .close()
        .expect("closed");
    let mut l = LoopData::default();
    l.set_native(rise, None).expect("a shape");
    s.add("Rise that spreads the seed", floor, l, &[trough]);
    for (side, name) in [(1.0, "right"), (-1.0, "left")] {
        // the first hole; the others are a live array
        let c = on_tray([side * 71.0, 25.0]);
        let id = s.circle(&format!("Drain, {name}"), floor, c, 4.5, &[drains]);
        let grid = GridArray {
            cols: 6,
            rows: 2,
            sx: 34.0,
            sy: 27.0,
            centres: true,
            rev_y: side < 0.0,
            ..GridArray::default()
        };
        arrays::create_for(&mut s.d, &std::iter::once(id).collect(), grid);
    }

    // the body with its four tenons as plain blocks; the toes are cut into their ends
    let shoulder = 0.3;
    let end = T + TOE;
    let half = |far: f64| -> Vec<Pt> {
        // along one end from the right corner to the left, `far` 1 for the back and −1 for the front
        let e = |v: f64| {
            if far > 0.0 {
                LONG - shoulder + v
            } else {
                shoulder - v
            }
        };
        let round = |x: f64| (0..=8).map(move |i| (x, f64::from(i) * 11.25_f64.to_radians()));
        let r = 12.0;
        let mut p: Vec<Pt> = round(1.0)
            .map(|(k, a)| [k * (TRAY_HALF - r + r * a.cos()), e(-r + r * a.sin())])
            .collect();
        for side in [1.0, -1.0] {
            let (u, v) = (side * FOOT_AT + FOOT / 2.0, side * FOOT_AT - FOOT / 2.0);
            p.extend([
                [u, e(0.0)],
                [u, e(end + shoulder)],
                [v, e(end + shoulder)],
                [v, e(0.0)],
            ]);
        }
        p.extend(
            round(-1.0)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|(k, a)| [k * (TRAY_HALF - r + r * a.cos()), e(-r + r * a.sin())]),
        );
        p
    };
    let mut outline = half(1.0);
    outline.extend(half(-1.0).into_iter().rev());
    let outline: Vec<Pt> = outline.into_iter().map(on_tray).collect();

    for (far, end_name) in [(1.0, "back"), (-1.0, "front")] {
        let e = |v: f64| if far > 0.0 { LONG + T + v } else { -T - v };
        for side in [1.0, -1.0] {
            let c = side * FOOT_AT;
            // everything past the panel that is no toe
            let mut waste = poly(
                &[
                    [c + 14.7, e(0.8)],
                    [c + 14.7, e(TOE + 4.0)],
                    [c - 14.7, e(TOE + 4.0)],
                    [c - 14.7, e(0.8)],
                ]
                .map(on_tray),
                true,
            );
            for (at, long) in [(-9.7, 8.5), (0.0, TOE), (9.7, 8.5)] {
                let r = 3.1;
                let mut toe: Vec<Pt> = vec![[c + at + r, e(-1.0)]];
                toe.extend((0..=16).map(|i| {
                    let a = f64::from(i) * 11.25_f64.to_radians();
                    [c + at + r * a.cos(), e(long - r + r * a.sin())]
                }));
                toe.push([c + at - r, e(-1.0)]);
                let toe: Vec<Pt> = toe.into_iter().map(on_tray).collect();
                let left = shapes::combine(&[&waste, &poly(&toe, true)], BoolOp::Subtract, false);
                waste = left
                    .into_iter()
                    .next()
                    .expect("the waste goes round the toes");
            }
            s.add(&format!("Toes, {end_name}"), joint, waste, &[toes]);
        }
    }
    // a bevel along both landing edges, drawn between the ends so that the tenons stay square
    let edges = s.op("Soften the landing edges", OpKind::Online, 1.7, VBIT, 0.0);
    for x in [TRAY_HALF, -TRAY_HALF] {
        let line = [[x, 12.0], [x, LONG - 12.0]].map(on_tray);
        s.add("Landing edge", out, poly(&line, false), &[edges]);
    }
    let cut = s.op("Cut out", OpKind::Outside, T, LARGE, 2.5);
    s.set(cut, |p| {
        (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(6.0), Some(7.0), Some(3.0));
        p.corners = Some("dogbone".into());
    });
    let id = s.add("Tray", out, poly(&outline, true), &[cut]);
    let (x, far) = (TRAY_HALF, LONG - 45.0);
    let tabs = [
        [x, 45.0],
        [x, far],
        [-x, 45.0],
        [-x, far],
        [0.0, shoulder],
        [0.0, LONG - shoulder],
    ];
    s.tabs_at(cut, id, &tabs.map(on_tray));
    s.done(notes::tray())
}

/// Both panes from one sheet of acrylic.
pub fn panes() -> ProjectFile {
    let w = WING_LONG - 0.8;
    let mut s = Sheet::new(260.0, 200.0, PANE, "acrylic", "acrylic");
    let lay = s.layer("Panes", "#2471a3");
    let cut = s.op("Cut out", OpKind::Outside, PANE, SMALL, 0.8);
    s.set(cut, |p| {
        (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(4.0), Some(5.0), Some(1.0));
    });
    let x = (260.0 - w) / 2.0;
    for (i, y) in [9.0, 105.0].into_iter().enumerate() {
        // a notch in the upper edge for a finger
        let mut p = vec![[x, y], [x + w, y], [x + w, y + PANE_LONG]];
        p.extend((0..=24).map(|k| {
            let a = -f64::from(k) * 7.5_f64.to_radians();
            [130.0 + 16.0 * a.cos(), y + PANE_LONG + 9.0 * a.sin()]
        }));
        p.push([x, y + PANE_LONG]);
        s.add(&format!("Pane {}", i + 1), lay, poly(&p, true), &[cut]);
    }
    s.done(notes::panes())
}

/// A scrap that tries every joint before the good boards are cut.
pub fn fit_test() -> ProjectFile {
    let mut s = Sheet::new(170.0, 100.0, T, "wood", "softwood");
    let (fit, out) = (
        s.layer("Joints", "#2471a3"),
        s.layer("Test tenon", "#c0392b"),
    );
    let wing = s.op("Groove for a wing", OpKind::Pocket, GROOVE, LARGE, 2.0);
    let pane = s.op("Groove for a pane", OpKind::Pocket, GROOVE, SMALL, 1.0);
    let foot = s.op("Mortise", OpKind::Pocket, T, SMALL, 1.5);
    s.set(foot, |p| p.corners = Some("dogbone".into()));
    let pole = s.op(
        "Holes for the pole and a dowel",
        OpKind::Bore,
        T,
        SMALL,
        1.5,
    );
    s.set(pole, |p| p.helix_a = Some(8.0));
    s.add(
        "Wing groove",
        fit,
        boxed([48.0, 84.0], 60.0, T + WING_PLAY),
        &[wing],
    );
    s.add(
        "Pane groove",
        fit,
        boxed([48.0, 66.0], 60.0, PANE + PANE_PLAY),
        &[pane],
    );
    s.add(
        "Mortise",
        fit,
        boxed([32.0, 38.0], T + TENON_PLAY, FOOT + TENON_PLAY),
        &[foot],
    );
    s.circle("Ridge pole", fit, [60.0, 42.0], POLE, &[pole]);
    s.circle("Dowel", fit, [78.0, 42.0], 6.0, &[pole]);
    let cut = s.op("Cut out", OpKind::Outside, T, LARGE, 2.5);
    s.set(cut, |p| {
        (p.tabs, p.tab_n, p.tab_w, p.tab_h) = (true, Some(4.0), Some(6.0), Some(3.0));
    });
    s.add("Test tenon", out, boxed([130.0, 50.0], FOOT, 66.0), &[cut]);
    s.done(notes::fit_test())
}
