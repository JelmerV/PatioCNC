//! Curves everywhere AC2a: native drawing shapes, their records and lifted polylines, from outside the crate. A record is saved and
//! undone and changes nothing that is cut; a lifted polyline gives the program it gave; a native rectangle takes Finger joint as a legacy
//! one does; random edits keep a record and its outline one.
use patiocnc_core::commands::{self, curves};
use patiocnc_core::curve::primitive::PrimitiveValue as Value;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, Drawing, LinkedOffset, OffsetSide};
use patiocnc_core::tools::{self, fingers, ShapeTool, ToolContext};
use patiocnc_core::{generate, load_project, machines, post, save_project, stale, toolpath, Units};

type Pt = [f64; 2];
type Pt3 = [f64; 3];

fn blank() -> Document {
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    f.data.stock.w = 600.0;
    f.data.stock.h = 400.0;
    Document::new(f, String::new())
}

fn drawings() -> Vec<Drawing> {
    let star = |x, ratio| Drawing::Polygon {
        centre: [x, 120.0],
        radius: 22.0,
        angle: 0.7,
        corners: 6,
        ratio,
    };
    vec![
        Drawing::Rect {
            a: [10.0, 10.0],
            b: [70.0, 50.0],
            radius: 7.5,
        },
        Drawing::Ellipse {
            a: [90.0, 10.0],
            b: [150.0, 50.0],
        },
        star(40.0, None),
        star(120.0, Some(0.5)),
        Drawing::Circle {
            centre: [200.0, 40.0],
            radius: 15.0,
        },
    ]
}

/// Every drawing cut in another way, with a linked offset of the first.
fn design() -> (Document, Vec<ObjectId>) {
    let mut d = blank();
    let kinds = [OpKind::Outside, OpKind::Pocket, OpKind::VCarve];
    let mut ids = vec![];
    for (k, drawing) in drawings().iter().enumerate() {
        let id = curves::add_drawn(&mut d, drawing).expect("adds").value;
        commands::add_operation(&mut d, &Selection::from([id]), kinds[k % 3]).expect("cuts");
        ids.push(id);
    }
    let offset = Feature::Offset {
        offset: LinkedOffset {
            source: ids[0],
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    let made = commands::linked::put(&mut d, None, offset, None).expect("applies");
    made.value.expect("a linked offset");
    (d, ids)
}

fn keys(d: &ProjectData) -> Vec<toolpath::OpKey> {
    let mut m = d.machine_or_default().into_owned();
    machines::normalize(&mut m);
    toolpath::op_keys(d, &m, Units::Metric)
}

fn program(d: &ProjectData, units: Units) -> String {
    generate(d, units).expect("generates").gcode()
}

#[test]
fn a_record_alone_changes_the_file_and_nothing_that_is_cut() {
    let (mut d, ids) = design();
    let with = d.data().clone();
    let text = save_project(d.file()).expect("saves");
    assert_eq!(text.matches("\"pr\"").count(), ids.len());
    let n = curves::convert_to_paths(&mut d, &ids.iter().copied().collect()).expect("converts");
    assert_eq!(n.value, ids.len());
    let without = d.data().clone();
    assert!(!save_project(d.file()).expect("saves").contains("\"pr\""));
    assert_eq!(keys(&with), keys(&without));
    assert!(stale::stale_ops(&with, &without).is_empty());
    assert_eq!(with.groups, without.groups);
    for (a, b) in with.loops.iter().zip(&without.loops) {
        assert_eq!(a.pts, b.pts);
    }
    for units in [Units::Metric, Units::Imperial] {
        assert!(program(&with, units) == program(&without, units));
    }
    d.undo(Scope::All).expect("undo");
    assert_eq!(d.data().loops, with.loops);
    let back = load_project(&text).expect("opens");
    assert_eq!(back.data.loops, with.loops);
}

/// What is linked to a shape follows when that becomes a curve, a path or another size: the program is never one of the old outline.
#[test]
fn a_linked_offset_follows_every_conversion() {
    let mut d = blank();
    let l = shapes::new_circle([60.0, 60.0], 40.0, None);
    let id = commands::modify::add_shape(&mut d, l).unwrap().value;
    let one = Selection::from([id]);
    let offset = LinkedOffset {
        source: id,
        distance_mm: 2.0,
        side: OffsetSide::Inside,
    };
    let made = commands::linked::put(&mut d, None, Feature::Offset { offset }, None);
    made.expect("applies").value.expect("a linked offset");
    let inner = d.data().loops.iter().find(|l| l.id != id).unwrap().id;
    commands::add_operation(&mut d, &Selection::from([inner]), OpKind::Outside).unwrap();
    type Edit = fn(&mut Document, &Selection);
    let edits: [(f64, Edit); 3] = [
        (80.0, |d, s| {
            let r = curves::convert_to_curves(d, s, None).expect("converts");
            assert_eq!(r.value.shapes, 1);
        }),
        (50.0, |d, s| {
            let n = curves::set_primitive_value(d, s, Value::Width(50.0), false);
            assert_eq!(n.expect("sets").value, 1);
        }),
        (50.0, |d, s| {
            assert_eq!(curves::convert_to_paths(d, s).expect("converts").value, 1);
        }),
    ];
    for (width, edit) in edits {
        edit(&mut d, &one);
        let l = d.data().loops.iter().find(|l| l.id == inner).unwrap();
        let b = shapes::bbox(l).expect("an outline");
        assert!((b[2] - b[0] - (width - 4.0)).abs() < 0.03, "{b:?}");
        assert!(!program(d.data(), Units::Metric).is_empty());
    }
}

/// The places the tool goes to (mm), from the X, Y and Z words of a program in units of `unit` mm; an arc by points on it that a line
/// between them leaves by 0.002 mm at most.
fn places(gcode: &str, unit: f64) -> Vec<Pt3> {
    let (mut at, mut out) = ([0.0f64; 3], vec![]);
    // the motion that holds (G0 to G3), and the centre of an arc from its start
    let mut motion = 0;
    for line in gcode
        .lines()
        .map(|l| l.split(['(', ';']).next().unwrap_or(""))
    {
        let (from, mut centre) = (at, [0.0f64; 2]);
        let mut moved = false;
        for w in line.split_whitespace() {
            let number = || w[1..].parse::<f64>().expect("a number") * unit;
            match w.as_bytes()[0] {
                b'X' => at[0] = number(),
                b'Y' => at[1] = number(),
                b'Z' => at[2] = number(),
                b'I' => centre[0] = number(),
                b'J' => centre[1] = number(),
                b'G' => {
                    let code: f64 = w[1..].parse().expect("a code");
                    motion = if code < 4.0 { code as i32 } else { motion };
                    continue;
                }
                _ => continue,
            };
            moved = true;
        }
        if moved && motion >= 2 {
            out.extend(on_arc(from, at, centre, motion == 3));
        }
        if moved {
            out.push(at);
        }
    }
    out
}

/// Points on the arc from `from` to `to` round the centre `by` away from its start, `to` not among them.
fn on_arc(from: Pt3, to: Pt3, by: Pt, ccw: bool) -> Vec<Pt3> {
    let c = [from[0] + by[0], from[1] + by[1]];
    let r = by[0].hypot(by[1]);
    let angle = |p: Pt3| (p[1] - c[1]).atan2(p[0] - c[0]);
    let start = angle(from);
    let mut turn = (angle(to) - start).rem_euclid(std::f64::consts::TAU);
    if from == to {
        turn = std::f64::consts::TAU;
    } else if !ccw {
        turn -= std::f64::consts::TAU;
    }
    let step = 2.0 * (1.0 - 0.002 / r.max(0.004)).acos();
    let n = (turn.abs() / step).ceil() as usize;
    let at = |k: usize| {
        let part = k as f64 / n as f64;
        let (sin, cos) = (start + turn * part).sin_cos();
        let z = from[2] + (to[2] - from[2]) * part;
        [c[0] + r * cos, c[1] + r * sin, z]
    };
    (1..n).map(at).collect()
}

/// The lowest Z of a program.
fn deepest(gcode: &str) -> f64 {
    let z = gcode.split_whitespace().filter_map(|w| w.strip_prefix('Z'));
    z.filter_map(|z| z.parse::<f64>().ok())
        .fold(f64::INFINITY, f64::min)
}

/// `path` seen from above.
fn flat(path: &[Pt3]) -> Vec<Pt3> {
    path.iter().map(|p| [p[0], p[1], 0.0]).collect()
}

/// How far (mm) a point of `from` is from `path` at most.
fn farthest(from: &[Pt3], path: &[Pt3]) -> f64 {
    let to_path = |p: &Pt3| {
        let on = |w: &[Pt3]| {
            let d: Pt3 = std::array::from_fn(|i| w[1][i] - w[0][i]);
            let q: Pt3 = std::array::from_fn(|i| p[i] - w[0][i]);
            let dot = |a: &Pt3, b: &Pt3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let t = (dot(&q, &d) / dot(&d, &d).max(1e-12)).clamp(0.0, 1.0);
            let off: Pt3 = std::array::from_fn(|i| q[i] - t * d[i]);
            dot(&off, &off)
        };
        path.windows(2).map(on).fold(f64::INFINITY, f64::min).sqrt()
    };
    from.iter().map(to_path).fold(0.0, f64::max)
}

/// The path of a lifted polyline is the one of the polyline within what `docs/plans/all-curves-figures.md` found: an accuracy on
/// each side. Gouge and excess of lifted lines are held in `all_curves_baseline`.
#[test]
fn a_lifted_polyline_is_cut_as_it_was() {
    let zigzag = [[10.0, 10.0], [83.123, 17.4], [70.0, 60.0], [41.5, 33.333]];
    let shapes = [
        shapes::new_poly(&zigzag, true, None).unwrap(),
        shapes::new_rect([10.0, 10.0], [90.0, 60.0], 0.0, None),
        shapes::new_rect([10.0, 10.0], [90.0, 60.0], 9.0, None),
        shapes::new_ellipse([10.0, 10.0], [90.0, 60.0], None),
        shapes::new_circle([50.0, 50.0], 30.0, None),
    ];
    for (k, l) in shapes.into_iter().enumerate() {
        for kind in [OpKind::Outside, OpKind::Pocket] {
            let mut d = blank();
            let id = commands::modify::add_shape(&mut d, l.clone())
                .unwrap()
                .value;
            commands::add_operation(&mut d, &Selection::from([id]), kind).unwrap();
            commands::scripted::run(&mut d, None, |d| {
                let m = d.machine.get_or_insert_with(Default::default);
                machines::set_prop(m, "arcs", post::PropValue::Bool(false));
            })
            .unwrap();
            let was = program(d.data(), Units::Metric);
            let r = curves::convert_to_curves(&mut d, &Selection::from([id]), None).unwrap();
            assert_eq!(r.value.shapes, 1);
            let is = program(d.data(), Units::Metric);
            let (a, b) = (flat(&places(&was, 1.0)), flat(&places(&is, 1.0)));
            if kind == OpKind::Outside {
                let off = farthest(&a, &b).max(farthest(&b, &a));
                assert!(off < 0.02, "shape {k}: {off}");
            }
            let off = (deepest(&was) - deepest(&is)).abs();
            assert!(off < 0.02, "shape {k}, {kind:?}: {off} deeper or less deep");
        }
    }
}

/// The shape the tools drew for `d` before curve shapes.
fn legacy(d: &Drawing) -> LoopData {
    let made = match d.clone() {
        Drawing::Rect { a, b, radius } => Some(shapes::new_rect(a, b, radius, None)),
        Drawing::Ellipse { a, b } => Some(shapes::new_ellipse(a, b, None)),
        Drawing::Circle { centre, radius } => Some(shapes::new_circle(centre, radius, None)),
        Drawing::Polygon {
            centre: c,
            radius: r,
            angle,
            corners,
            ratio,
        } => shapes::new_polygon(c, r, angle, corners as usize, ratio, None),
        Drawing::Line { points, closed } => shapes::new_poly(&points, closed, None),
    };
    made.expect("drew")
}

/// How [`a_drawn_shape_is_cut_as_the_one_drawn_before`] cuts: with arcs (G2 and G3) or only lines, in millimetres or inches, with
/// tabs, and with a ramp and a lead-in.
#[derive(Clone, Copy, Debug, Default)]
struct Cutting {
    arcs: bool,
    inches: bool,
    tabs: bool,
    lead: bool,
}

/// What the tools drew before and draw now is cut the same: the walls within 0.02 mm, to the same depth, with
/// the same warnings. An on-line cut and a bore too, and the last two shapes are small.
#[test]
fn a_drawn_shape_is_cut_as_the_one_drawn_before() {
    let (a, b) = ([20.0, 20.0], [90.0, 65.0]);
    let zigzag = vec![[20.0, 20.0], [83.1, 27.4], [70.0, 60.0]];
    let polygon = |corners, ratio| Drawing::Polygon {
        centre: [60.0, 60.0],
        radius: 30.0,
        angle: 0.4,
        corners,
        ratio,
    };
    let circle = Drawing::Circle {
        centre: [50.0, 50.0],
        radius: 14.0,
    };
    let sharp = Drawing::Rect { a, b, radius: 0.0 };
    let drawn = [
        sharp,
        Drawing::Rect { a, b, radius: 9.0 },
        Drawing::Ellipse { a, b },
        circle.clone(),
        polygon(6, None),
        polygon(5, Some(0.5)),
        Drawing::Line {
            points: zigzag.clone(),
            closed: true,
        },
        Drawing::Line {
            points: zigzag,
            closed: false,
        },
        Drawing::Rect {
            a,
            b: [28.0, 25.0],
            radius: 1.5,
        },
        Drawing::Circle {
            centre: a,
            radius: 3.0,
        },
    ];
    let cut = |l: LoopData, kind: OpKind, how: Cutting| {
        let mut d = blank();
        let id = commands::modify::add_shape(&mut d, l).unwrap().value;
        commands::add_operation(&mut d, &Selection::from([id]), kind).unwrap();
        commands::scripted::run(&mut d, None, |d| {
            let m = d.machine.get_or_insert_with(Default::default);
            machines::set_prop(m, "arcs", post::PropValue::Bool(how.arcs));
            for o in &mut d.ops {
                // (a new profile takes the side of the last one)
                o.p.kind = kind;
                o.p.tabs = how.tabs;
                if how.lead {
                    (o.p.ramp, o.p.lead) = (true, Some(2.0));
                }
            }
        })
        .unwrap();
        let units = [Units::Metric, Units::Imperial][usize::from(how.inches)];
        let p = generate(d.data(), units)?;
        let codes: Vec<_> = p.notes.iter().map(|n| n.code).collect();
        Ok::<_, String>((p.gcode(), codes))
    };
    let kinds = [
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
        OpKind::VCarve,
        OpKind::Chamfer,
        OpKind::Drill,
        OpKind::Bore,
        OpKind::Draw,
    ];
    let lines = Cutting::default();
    let arcs = Cutting {
        arcs: true,
        ..lines
    };
    let cuttings = [
        lines,
        arcs,
        Cutting {
            inches: true,
            ..arcs
        },
        Cutting {
            tabs: true,
            ..lines
        },
        Cutting { lead: true, ..arcs },
    ];
    let mut compared = 0;
    for how in cuttings {
        // with arcs, a straight cut may be 0.03 mm from the arc it is written as (`arcs::MAX_SAGITTA`)
        let within = if how.arcs { 0.05 } else { 0.02 };
        for (drawing, kind) in drawn.iter().flat_map(|d| kinds.map(|k| (d, k))) {
            let profile = matches!(kind, OpKind::Outside | OpKind::Inside | OpKind::Online);
            // tabs, ramps and lead-ins are for the profiles; a V-carve has no arcs, and takes most of the time
            if (how.tabs || how.lead) && !profile || how.arcs && kind == OpKind::VCarve {
                continue;
            }
            let on = format!("{kind:?} of {drawing:?}, {how:?}");
            let was = cut(legacy(drawing), kind, how);
            let is = cut(drawing.shape().expect("draws"), kind, how);
            let (was, is) = match (was, is) {
                (Ok(was), Ok(is)) => (was, is),
                // such as an outside cut of an open line
                (was, is) => {
                    assert_eq!(was.err(), is.err(), "{on}");
                    continue;
                }
            };
            compared += 1;
            assert_eq!(was.1, is.1, "{on}: the notes");
            let unit = if how.inches { 25.4 } else { 1.0 };
            let (a, b) = (places(&was.0, unit), places(&is.0, unit));
            assert_eq!(a.is_empty(), b.is_empty(), "{on}");
            let apart = |a: &[Pt3], b: &[Pt3]| farthest(a, b).max(farthest(b, a));
            if !matches!(kind, OpKind::Pocket | OpKind::VCarve) && a.len() > 1 {
                // the cut starts on the same corner or up to 0.4 mm along from there: the plunge, the ramp and the tabs go along, and a
                // lead-in turns with the outline
                let off = apart(&a, &b);
                assert!(off < if how.lead { 0.6 } else { 0.4 }, "{on}: {off}");
                let walls = if how.lead {
                    let plain = Cutting { lead: false, ..how };
                    let plain = cut(legacy(drawing), kind, plain).expect("cuts");
                    farthest(&flat(&places(&plain.0, unit)), &flat(&b))
                } else {
                    apart(&flat(&a), &flat(&b))
                };
                assert!(walls < within, "{on}: the walls, {walls}");
            }
            // the box of the whole path, the deepest cut included
            let ends = |p: &[Pt3]| -> [f64; 6] {
                std::array::from_fn(|i| {
                    let of = p.iter().map(|q| if i < 3 { q[i] } else { -q[i - 3] });
                    of.fold(f64::INFINITY, f64::min)
                })
            };
            let off = (ends(&a).iter().zip(ends(&b)))
                .filter(|(p, q)| *p != q)
                .map(|(p, q)| (p - q).abs())
                .fold(0.0, f64::max);
            // (the V goes on into a rounded corner as far as the points of its outline lead it)
            let within = match kind {
                OpKind::VCarve => 0.12,
                _ if how.lead => 0.06,
                _ => within,
            };
            assert!(off < within, "{on}: the box, {off}");
        }
    }
    assert_eq!(compared, 209);
}

/// Every design tool takes a drawn shape as it took the one drawn before: it is offered or refused for the same reason, and with its
/// default settings it plans as many edits.
#[test]
fn every_design_tool_takes_a_drawn_shape_as_the_one_drawn_before() {
    let points = vec![[20.0, 20.0], [83.1, 27.4], [70.0, 60.0]];
    let closed = true;
    let mut all = drawings();
    all.push(Drawing::Line { points, closed });
    for drawing in all {
        let of = |l: LoopData| {
            let mut d = blank();
            let id = commands::modify::add_shape(&mut d, l).unwrap().value;
            let other = shapes::new_rect([30.0, 30.0], [130.0, 45.0], 0.0, None);
            let other = commands::modify::add_shape(&mut d, other).unwrap().value;
            let mut said = vec![];
            for sel in [Selection::from([id]), Selection::from([id, other])] {
                d.set_selection(sel);
                let ctx = ToolContext::of(&d);
                for t in tools::REGISTRY {
                    let of = t.descriptor();
                    if of.id == tools::to_curve::ID {
                        continue; // for what is no curve yet
                    }
                    let why = t.available(&ctx).err().map(|e| format!("{e:?}"));
                    let plan = t.plan(&ctx, &Values::defaults(of.fields));
                    said.push((of.id, why, plan.map(|p| p.edits.len()).ok()));
                }
            }
            said
        };
        let (was, is) = (of(legacy(&drawing)), of(drawing.shape().expect("draws")));
        for (was, is) in was.iter().zip(&is) {
            assert_eq!(was, is, "{drawing:?}");
        }
    }
}

/// Clean up's Simplify thins a drawn line as it thinned a polyline, and leaves it a curve shape.
#[test]
fn clean_up_simplifies_a_drawn_line() {
    let points = vec![[0.0, 0.0], [20.0, 0.05], [40.0, 0.0], [40.0, 30.0]];
    let closed = false;
    let l = Drawing::Line { points, closed }.shape().expect("draws");
    let rect = Drawing::Rect {
        a: [0.0, 0.0],
        b: [0.05, 9.0],
        radius: 0.0,
    };
    let mut all = [l, rect.shape().expect("draws")];
    let rect = all[1].clone();
    let scope = [0, 1].into();
    assert_eq!(patiocnc_core::cleanup::simplify(&mut all, &scope, 0.1), 1);
    let c = all[0].native().expect("a curve").contour();
    assert_eq!(c.node_count(), 3);
    assert_eq!(all[1], rect, "what was drawn as a rectangle stays one");
}

#[test]
fn finger_joint_takes_a_native_rectangle_as_a_legacy_one() {
    let cut = |turn: f64, native: bool| {
        let mut d = blank();
        let (a, b) = ([20.0, 30.0], [140.0, 110.0]);
        let mut l = if native {
            Drawing::Rect { a, b, radius: 0.0 }.shape().expect("draws")
        } else {
            shapes::new_rect(a, b, 0.0, None)
        };
        if turn != 0.0 {
            shapes::rotate_about(&mut l, 80.0, 70.0, turn);
        }
        let id = commands::modify::add_shape(&mut d, l).unwrap().value;
        d.set_selection(Selection::from([id]));
        let mut v = Values::defaults(fingers::FINGERS.descriptor().fields);
        let tools = d.data().tools.clone();
        v.set(
            fingers::WIDTH,
            FieldValue::Length(15.0),
            &FieldContext { tools: &tools },
        )
        .expect("a setting");
        fingers::FINGERS
            .plan(&ToolContext::of(&d), &v)
            .ok()
            .map(|plan| {
                commands::tools::commit(&mut d, &plan).expect("applies");
                d.data().loops.clone()
            })
    };
    let points = |v: Option<Vec<LoopData>>| {
        v.map(|v| v.into_iter().map(|l| (l.pts, l.fj)).collect::<Vec<_>>())
    };
    let legacy = points(cut(0.0, false)).expect("cuts");
    assert!(legacy.iter().all(|l| l.1.is_some()));
    assert_eq!(points(cut(0.0, true)), Some(legacy));
    // its box is not the rectangle any more
    assert_eq!(points(cut(30.0, true)), points(cut(30.0, false)));
}

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n - 1)
    }
}

/// Whatever is done to drawn shapes, a record builds the outline beside it: the file opens again with the same shapes, and Undo goes
/// all the way back.
#[test]
fn random_edits_keep_record_and_outline_one() {
    let mut kept = 0;
    for seed in 1..=60u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut d = blank();
        for drawing in drawings() {
            curves::add_drawn(&mut d, &drawing).expect("adds");
        }
        let began = d.data().loops.clone();
        let steps = d.history().undo_len();
        for _ in 0..12 {
            let all: Vec<ObjectId> = d.data().loops.iter().map(|l| l.id).collect();
            let sel = Selection::from([all[r.below(all.len())], all[r.below(all.len())]]);
            let v = 5.0 + 60.0 * r.unit();
            let turn = [90.0, 180.0, 37.0, -11.3][r.below(4)];
            let (x, y) = (0.5 + r.unit(), 0.5 + r.unit());
            let mut each = |f: &dyn Fn(&mut LoopData)| {
                commands::edit_shapes(&mut d, None, &sel, false, f).expect("edits");
            };
            match r.below(9) {
                0 => each(&|l| shapes::translate(l, v, -v)),
                1 => each(&|l| shapes::rotate_about(l, 100.0, 90.0, turn)),
                2 => each(&|l| shapes::mirror_x(l, v)),
                3 => each(&|l| shapes::mirror_y(l, v)),
                4 => each(&|l| shapes::scale_about(l, 50.0, 50.0, x, y)),
                5 => each(&|l| shapes::scale_about(l, 50.0, 50.0, x, x)),
                6 => drop(curves::reverse_curves(&mut d, &sel).expect("reverses")),
                7 => {
                    let v = [Value::Width(v), Value::Height(v), Value::Radius(v / 8.0)][r.below(3)];
                    curves::set_primitive_value(&mut d, &sel, v, false).expect("sets");
                }
                _ => {
                    let id = *sel.iter().next().expect("one");
                    let c = curves::shape_to_edit(&d, id).expect("a curve");
                    let c = c.native().expect("a curve").contour();
                    let p = c.segs[0].to();
                    let c = c.with_node(1, [p[0] + 1.0, p[1] + 1.0]).expect("moves");
                    curves::set_contour(&mut d, id, c, false).expect("sets");
                }
            }
        }
        for l in &d.data().loops {
            let n = l.native().expect("still a curve");
            if let Some(p) = n.primitive() {
                kept += 1;
                assert!(
                    p.matches(n.contour(), n.error_bound()),
                    "seed {seed}: {p:?}"
                );
            }
        }
        let text = save_project(d.file()).expect("saves");
        let back = load_project(&text).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(back.data.loops, d.data().loops, "seed {seed}");
        while d.history().undo_len() > steps {
            d.undo(Scope::All).expect("undo");
        }
        assert_eq!(d.data().loops, began, "seed {seed}");
    }
    assert!(kept > 60, "{kept} records left");
}
