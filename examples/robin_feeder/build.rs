//! The robin feeder as one PatioCNC project: the board, its tools and its operations, and the small blank for the breast, in cutting order.
use super::design::*;
use super::notes;
use patiocnc_core::curve::Contour;
use patiocnc_core::flute::{Curve, Flute, Profile};
use patiocnc_core::ids::{self, LayerId, ObjectId, OperationId};
use patiocnc_core::model::{
    Layer, LoopData, Operation, ProjectData, ProjectFile, ShapeGroup, Stock, TextSpec,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, TileFill};
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::sheets::{plug_stock, PlugPlace};
use patiocnc_core::text::{text_loops, Align, TextStyle};

const FLAT: &str = "8 mm flat end mill";
const EDGE: &str = "6 mm flat end mill";
const SMALL: &str = "4 mm flat end mill";
const VBIT: &str = "90° V-bit (6 mm)";

/// Where the parts lie, all with their outside up and the grain along the board. They are 17 mm apart: twice the cutter and a little, or
/// the cut round one part would go through the tabs of the next.
pub fn on_panel(front: bool, p: Pt) -> Pt {
    [if front { 16.0 } else { 333.0 } + p[1], 109.0 - p[0]]
}
pub fn on_wing_piece(side: f64, p: Pt) -> Pt {
    [if side > 0.0 { 16.0 } else { 247.0 } + p[0], 413.0 + p[1]]
}
pub fn on_tray(p: Pt) -> Pt {
    [16.0 + T + TOE + p[1], 308.0 - p[0]]
}
pub fn on_ring(p: Pt) -> Pt {
    [277.0 + p[1], 308.0 - p[0]]
}
pub fn on_beam(p: Pt) -> Pt {
    [16.0 + p[0], 606.0 + p[1]]
}
/// The feather that the wings repeat lies in the empty corner of the board.
const MASTER: Pt = [560.0, 300.0];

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
    fn new() -> Self {
        let mut d = shapes::blank_project().data;
        (d.stock.w, d.stock.h, d.stock.t) = (BOARD[0], BOARD[1], T);
        (d.stock.mat, d.stock.cut) = ("wood".into(), "softwood".into());
        for t in &mut d.tools {
            // the same file on every run, and the cutting length the deepest cuts need
            let (id, flute) = match t.name.as_str() {
                FLAT => ("robin-flat-8", 22.0),
                EDGE => ("robin-flat-6", 22.0),
                SMALL => ("robin-flat-4", 15.0),
                VBIT => ("robin-v90", 0.0),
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
    fn curve(
        &mut self,
        name: &str,
        lay: LayerId,
        c: &Contour,
        on: impl Fn(Pt) -> Pt,
        ops: &[OperationId],
    ) -> ObjectId {
        self.add(name, lay, native(moved(c, on)), ops)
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
fn native(c: Contour) -> LoopData {
    let mut l = LoopData::default();
    l.set_native(c, None).expect("a closed curve is a shape");
    l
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
    native(c)
}

/// A rim of the board's own wood round the hole for the beak: it stays when the pocket is cut.
fn collar() -> LoopData {
    let (x, z) = (T / 2.0 + COLLAR, [BEAM[0] - COLLAR, BEAM[1] + COLLAR]);
    let (a, b) = (on_panel(true, [x, z[0]]), on_panel(true, [-x, z[1]]));
    shapes::new_rect(a, b, 5.0, None)
}

/// The breast as a pocket in the front, and the red wood that fits it, on a blank of its own. The eyes and the collar stand in the
/// pocket and go through the red wood.
fn inlay(s: &mut Sheet, lay: LayerId, face: Vec<ObjectId>) {
    let sel: Selection = face.iter().copied().collect();
    linked::add_inlay(&mut s.d, &sel, Some(lay)).expect("the breast is closed");
    let (pocket, plug) = (s.d.ops[0].id, s.d.ops[1].id);
    for (o, name) in s.d.ops.iter_mut().zip([
        "Pocket for the breast",
        "The breast, from red wood (optional)",
    ]) {
        o.name = name.into();
        o.p.depth = POCKET;
        o.p.tool = "robin-v90".into();
        o.p.tool2 = Some("robin-flat-8".into());
    }
    let board = Stock {
        w: 210.0,
        h: 130.0,
        t: 5.0,
        mat: "darkwood".into(),
        ..plug_stock(&s.d.stock)
    };
    let center_mm = [board.w / 2.0, board.h / 2.0];
    shapes::put_plug_on_sheet(&mut s.d, pocket, plug, &PlugPlace::New(board))
        .expect("there is room");
    let feature = Feature::InlayPlug {
        pocket,
        plug,
        sources: face,
        center_mm,
        turn_deg: None,
    };
    let group = s.d.groups[0].id;
    linked::put(&mut s.d, Some(group), feature, Some(lay)).expect("the sheet holds it");
}

pub fn project() -> ProjectFile {
    let mut s = Sheet::new();
    let (red, carve, words, tile, joint, out) = (
        s.layer("Red breast", "#d35400"),
        s.layer("Robin and branch", "#6e4b2a"),
        s.layer("Lettering", "#c0392b"),
        s.layer("Feathers", "#3d7a37"),
        s.layer("Joints and trough", "#8e44ad"),
        s.layer("Outlines", "#2471a3"),
    );
    // the breast and what is carved in the outside of the front
    let on = |p: Pt| on_panel(true, p);
    let mut face = vec![s.curve("Red breast", red, &breast(), on, &[])];
    for (side, name) in [(-1.0, "left"), (1.0, "right")] {
        let c = on([side * EYE[0], EYE[1]]);
        face.push(s.circle(&format!("Eye, {name}"), red, c, EYE_WIDE, &[]));
    }
    face.push(s.add("Collar of the beak", red, collar(), &[]));
    inlay(&mut s, red, face);

    // then everything else for the V-bit, then everything for the small end mill, and the outlines
    let feathers = s.op("Wing feathers", OpKind::VCarve, 3.0, VBIT, 0.0);
    let faces = s.op(
        "Leaves, lettering, glint in the eyes",
        OpKind::VCarve,
        3.0,
        VBIT,
        0.0,
    );
    let strokes = s.op("Belly feathers and stems", OpKind::Flute, 2.0, VBIT, 0.0);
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
    let knots = s.op("Room for the knots", OpKind::Bore, 7.0, SMALL, 0.0);
    let holes = s.op("Holes for the cord", OpKind::Drill, T, SMALL, 2.0);
    let slots = s.op("Mortises", OpKind::Pocket, T, SMALL, 0.0);
    s.set(slots, |p| p.corners = Some("dogbone".into()));
    let drains = s.op("Drains", OpKind::Pocket, TROUGH, SMALL, 0.0);
    let trough = s.op("Trough", OpKind::Pocket, TROUGH, FLAT, 0.0);
    // the trough comes first, with the tool that also clears the pocket for the breast
    s.d.ops.rotate_right(1);
    let hole = s.op("Inside of the ring", OpKind::Inside, T, EDGE, 0.0);
    s.set(hole, |p| {
        (p.tabs, p.tab_w, p.tab_h) = (true, Some(7.0), Some(3.0));
    });
    let cut = s.op("Cut out", OpKind::Outside, T, EDGE, 0.0);
    s.set(cut, |p| {
        // the shoulders close on the panels whatever the width of the tool, and the notches for it are in the tenons, out of sight
        p.corners = Some("tbone-short".into());
        (p.tabs, p.tab_w, p.tab_h) = (true, Some(7.0), Some(3.0));
    });
    let mut tabs: Vec<(ObjectId, Pt)> = vec![];

    for front in [true, false] {
        let on = |p: Pt| on_panel(front, p);
        for (name, corners) in mortises(PLAY) {
            s.add(name, joint, poly(&corners.map(on), true), &[slots]);
        }
        s.circle("Knot", joint, on(CORD), KNOT, &[knots]);
        s.circle("Cord", joint, on(CORD), FINE, &[holes]);
        let name = if front { "Robin, front" } else { "Robin, back" };
        let id = s.curve(name, out, &robin(), on, &[cut]);
        for p in [[80.0, 200.0], [-80.0, 200.0], [84.0, 60.0], [-84.0, 60.0]] {
            tabs.push((id, on(p)));
        }
    }

    // the robin's belly
    let on = |p: Pt| on_panel(true, p);
    for (side, name) in [(-1.0, "left"), (1.0, "right")] {
        // the light in both eyes comes from the same side
        let glint = on([side * EYE[0] + 1.9, EYE[1] + 2.1]);
        s.circle(&format!("Glint, {name}"), carve, glint, 3.4, &[faces]);
    }
    for p in belly() {
        s.add("Feather", carve, poly(&p.map(on), false), &[strokes]);
    }

    // three words that the maker can change, in a branch
    let on = |p: Pt| on_panel(false, p);
    for (line, z) in [("EARLY", 156.0), ("BIRDS", 140.0), ("WELCOME", 124.0)] {
        s.text(line, 10.0, words, on([0.0, z]), -90.0, faces);
    }
    let w = wreath();
    for side in [1.0, -1.0] {
        let m = |p: Pt| on([side * p[0], p[1]]);
        let stem: Vec<Pt> = w.stem.iter().map(|&p| m(p)).collect();
        s.add("Stem", carve, poly(&stem, false), &[strokes]);
        for &[a, b] in &w.leaves {
            s.add("Leaf", carve, blade(m(a), m(b)), &[faces]);
        }
        for &p in &w.berries {
            s.circle("Berry", carve, m(p), 4.4, &[faces]);
        }
    }

    // the wings: one feather and the one above it, half a feather aside, repeated over both
    let mut master = vec![];
    for at in [[0.0, 0.0], [FEATHER / 2.0, Wing::row()]] {
        for (name, c) in feather() {
            let on = |p: Pt| [MASTER[0] + at[0] + p[0], MASTER[1] + at[1] + p[1]];
            master.push(s.curve(&format!("{name} (tile)"), tile, &c, on, &[]));
        }
    }
    for (side, name) in [(1.0, "Right wing"), (-1.0, "Left wing")] {
        let on = |p: Pt| on_wing_piece(side, p);
        let outline: Vec<Pt> = Wing::outline().into_iter().map(on).collect();
        let wing = s.add(name, out, poly(&outline, true), &[cut]);
        // no tab on a shoulder, where its stub would hold the joint open: at the ridge the maker saws them off with the 45°, and the ends
        // of the tenons are sanded level
        let (mid, [v0, v1]) = ((BODY[0] + BODY[1]) / 2.0, Wing::tenon());
        for p in [
            [mid - 65.0, Wing::width()],
            [mid, Wing::width()],
            [mid + 65.0, Wing::width()],
            [0.0, (v0 + v1) / 2.0],
            [WING_LONG, (v0 + v1) / 2.0],
        ] {
            tabs.push((wing, on(p)));
        }
        // the feathers stay inside a line near the edge, and off the tenons
        let offset = LinkedOffset {
            source: wing,
            distance_mm: MARGIN,
            side: OffsetSide::Inside,
        };
        let field = linked::put(&mut s.d, None, Feature::Offset { offset }, Some(tile));
        let field = *field.expect("the wing is closed").first().expect("a field");
        let mut keep_outs = vec![];
        for (u0, u1) in [(-1.0, T + 2.0), (WING_LONG - T - 2.0, WING_LONG + 1.0)] {
            let [v0, v1] = Wing::tenon();
            let (a, b) = (on([u0, v0 - 1.0]), on([u1, v1 + 1.0]));
            let l = shapes::new_rect(a, b, 0.0, None);
            keep_outs.push(s.add("No feathers on the tenon", tile, l, &[]));
        }
        // the lattice starts at the tip of a feather of the eave
        let l = s.d.loops.iter().find(|l| l.id == field).expect("the field");
        let b = shapes::bbox(l).expect("it has points");
        let tip = on([BODY[0] + 3.5 * FEATHER, 0.0]);
        let fill = TileFill {
            boundary: field,
            keep_outs,
            pattern: Pattern::Custom {
                shapes: master.clone(),
                origin_mm: MASTER,
                size_mm: [FEATHER, 2.0 * Wing::row()],
            },
            offset_mm: [0, 1].map(|k| tip[k] - (b[k] + b[k + 2]) / 2.0),
            rotation_deg: 0.0,
            // the edge of a feather may stop at the side of the wing, but no scraps of barbs
            edges: EdgeTreatment::Trim { min_area_mm2: 12.0 },
        };
        let made = linked::put(&mut s.d, None, Feature::Tile { fill }, Some(tile));
        let made = made.expect("the feathers fit");
        shapes::assign_to_op(&mut s.d.loops, &made, Some(feathers));
    }

    // the tray, with four ways out under the ring for the rain
    let (x, y) = (TRAY_HALF - RIM, [RIM, LONG - RIM]);
    let (a, b) = (on_tray([x, y[0]]), on_tray([-x, y[1]]));
    s.add(
        "Trough",
        joint,
        shapes::new_rect(a, b, 10.0, None),
        &[trough],
    );
    for side in [1.0, -1.0] {
        for y in DRAINS {
            let h = DRAIN / 2.0;
            let a = on_tray([side * (TRAY_HALF + FINE), y - h]);
            let b = on_tray([side * (x - FINE), y + h]);
            s.add("Drain", joint, shapes::new_rect(a, b, 0.0, None), &[drains]);
        }
    }
    // the ring, as wide as the rim
    let (a, b) = (on_ring([x, y[0]]), on_ring([-x, y[1]]));
    let inner = shapes::new_rect(a, b, 10.0, None);
    let inner = s.add("Ring, inside", joint, inner, &[hole]);
    let mut inside = [40.0, LONG - 40.0]
        .iter()
        .flat_map(|&y| [x, -x].map(|x| (inner, on_ring([x, y]))))
        .collect::<Vec<_>>();
    inside.extend(y.map(|y| (inner, on_ring([0.0, y]))));
    let outline: Vec<Pt> = ring().into_iter().map(on_ring).collect();
    let id = s.add("Ring", out, poly(&outline, true), &[cut]);
    for y in [55.0, LONG - 55.0] {
        tabs.extend([1.0, -1.0].map(|k| (id, on_ring([k * TRAY_HALF, y]))));
    }
    let outline: Vec<Pt> = tray().into_iter().map(on_tray).collect();
    let id = s.add("Tray", out, poly(&outline, true), &[cut]);
    for y in [45.0, LONG / 2.0, LONG - 45.0] {
        tabs.extend([1.0, -1.0].map(|k| (id, on_tray([k * TRAY_HALF, y]))));
    }

    let id = s.curve("Beam with the beak", out, &beam(), on_beam, &[cut]);
    for x in [70.0, 190.0] {
        tabs.extend([0.0, BEAM[1] - BEAM[0]].map(|z| (id, on_beam([x, z]))));
    }

    for (op, tabs) in [(cut, tabs), (hole, inside)] {
        let at = tabs
            .iter()
            .map(|&(id, p)| shapes::tab_anchor(&s.d.loops, id, p).expect("a shape"))
            .collect();
        s.set(op, |p| p.tab_pts = Some(at));
    }
    s.done(notes::text())
}
